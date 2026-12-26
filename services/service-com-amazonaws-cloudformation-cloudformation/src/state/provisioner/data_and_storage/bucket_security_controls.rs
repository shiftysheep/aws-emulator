// SPDX-License-Identifier: CC0-1.0

//! The SECURITY CONTROLS an `AWS::S3::Bucket` declares — its canned ACL, its S3 Object Lock
//! configuration and its attribute-based access control — as the Amazon S3 requests that put
//! them on the bucket.
//!
//! Each of the three is a control the bucket ENFORCES rather than a value it merely reports: a
//! canned ACL names who may read or write the bucket and its ACL, an Object Lock configuration
//! is what makes a write retained for the period it states, and ABAC is what makes the bucket's
//! tags decide access to it. A declaration whose control never reaches the bucket leaves the
//! bucket in the state it was CREATED in — the owner's own `FULL_CONTROL` grant, no lock, no
//! ABAC — so a caller reading the stack believes a control is live that is not.
//!
//! None of the three is a member of `CreateBucket`'s payload, so each is applied where Amazon S3
//! publishes it:
//!
//! * `AccessControl` is the `x-amz-acl` of the `CreateBucket` itself — "a canned access control
//!   list (ACL) that grants predefined permissions to the bucket" — translated out of the
//!   template's own PascalCase spelling into the wire spelling that header carries
//!   ([`CANNED_ACL_WIRE_SPELLINGS`]), beside the `x-amz-object-ownership` the declaration's own
//!   `OwnershipControls` asks for, because Amazon S3 judges those two together;
//! * `ObjectLockConfiguration` is a `PutObjectLockConfiguration` ("places an Object Lock
//!   configuration on the specified bucket"), on a bucket whose `ObjectLockEnabled` made the
//!   create ask for Object Lock in the first place — "Object Lock works only in versioned
//!   buckets", which enabling it at create time is what establishes;
//! * `AbacStatus` is a `PutBucketAbac` ("sets the attribute-based access control (ABAC)
//!   property of the general purpose bucket"), whose whole payload is the status asked for.
//!
//! Every value travels as the template wrote it apart from the canned ACL, whose two spellings
//! this module reconciles, so Amazon S3's own deserializer and handler are what judge it.

use super::*;

/// The property an `AWS::S3::Bucket` declares its canned ACL under, as the template spells it.
pub(in crate::state) const ACCESS_CONTROL: &str =
    crate::state::property_validation::enum_properties::S3_ACCESS_CONTROL;

/// The property an `AWS::S3::Bucket` declares its Object Lock configuration under, and the flag
/// that asks for Object Lock to be enabled on the bucket at all.
pub(in crate::state) const OBJECT_LOCK_CONFIGURATION: &str = "ObjectLockConfiguration";
pub(in crate::state) const OBJECT_LOCK_ENABLED: &str = "ObjectLockEnabled";

/// The property an `AWS::S3::Bucket` declares its attribute-based access control under, and the
/// member the API's own container states the status as.
pub(in crate::state) const ABAC_STATUS: &str =
    crate::state::property_validation::enum_properties::S3_ABAC_STATUS;
const ABAC_STATUS_MEMBER: &str = "Status";

/// The canned ACL each value of this type's schema names, in the spelling `x-amz-acl` carries.
///
/// The two sides spell the same ACL differently: the template's set is the PascalCase one the
/// type's schema states
/// ([`crate::state::property_validation::enum_properties::S3_ACCESS_CONTROL_VALUES`]) while the
/// API takes Amazon S3's own `BucketCannedACL` (`smithy_query(query="shape",
/// shape="BucketCannedACL")` of the `s3` model), whose values are the hyphenated lower-case
/// forms below. The declaration is held to the first set before anything is provisioned, so a
/// value this table does not name never reaches the create.
const CANNED_ACL_WIRE_SPELLINGS: &[(&str, &str)] = &[
    ("AuthenticatedRead", "authenticated-read"),
    ("AwsExecRead", "aws-exec-read"),
    ("BucketOwnerFullControl", "bucket-owner-full-control"),
    ("BucketOwnerRead", "bucket-owner-read"),
    ("LogDeliveryWrite", "log-delivery-write"),
    ("Private", "private"),
    ("PublicRead", "public-read"),
    ("PublicReadWrite", "public-read-write"),
];

/// Whether the declaration asks for S3 Object Lock to be enabled on the bucket.
///
/// "ObjectLockEnabled — indicates whether this bucket has an Object Lock configuration enabled"
/// (this type's own property), and a bucket that carries an `ObjectLockConfiguration` has one
/// too: the configuration states `ObjectLockEnabled: Enabled` itself, and S3 takes an Object
/// Lock configuration only on a bucket Object Lock is enabled on. Enabling it is what
/// `CreateBucket$ObjectLockEnabledForBucket` does, so this is read BEFORE the create rather
/// than applied after it.
pub(in crate::state) fn object_lock_wanted(properties: &Value) -> bool {
    let flag = properties
        .as_object()
        .and_then(|stated| declared_flag(stated, OBJECT_LOCK_ENABLED));
    flag == Some(true)
        || declared_text(
            properties.get(OBJECT_LOCK_CONFIGURATION).unwrap_or(&Value::Null),
            OBJECT_LOCK_ENABLED,
        )
        .is_some()
}

/// Apply the SECURITY CONTROLS `properties` declares to the bucket named `bucket`, each through
/// the one call Amazon S3 publishes for it. A declaration that states none of them makes no call
/// at all.
///
/// One function for the three, AWAITED THROUGH A BOX by the create
/// ([`super::configure_bucket`]) for the reason
/// [`super::bucket_access_controls::apply_access_controls`] states: the create runs inside a
/// chain of in-process service calls, and each step holds its awaited futures in the frame that
/// polls it.
pub(super) async fn apply_security_controls(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    client: &::aws_sdk_s3::Client,
    region: &str,
    bucket: &str,
    properties: &Value,
) -> Result<(), Refusal> {
    // "ObjectLockConfiguration — places an Object Lock configuration on the specified bucket"
    // (`PutObjectLockConfiguration`): the whole configuration is that one call, so the default
    // retention a template states is the retention a write to the bucket really takes.
    if let Some(configuration) = declared_object_lock_configuration(properties)? {
        Box::pin(
            client
                .put_object_lock_configuration()
                .bucket(bucket)
                .object_lock_configuration(configuration)
                .send(),
        )
        .await
        .map_err(|error| s3_refusal_of(&error))?;
    }
    // "AbacStatus — the ABAC status of the general purpose bucket" (`PutBucketAbac`): the status
    // is that call's whole payload, so a bucket a template turns ABAC on for really has it on —
    // which is what decides whether its tags govern access to it.
    if let Some(status) = declared_abac_status(properties) {
        Box::pin(put_bucket_abac(ctx, region, bucket, &status)).await?;
    }
    Ok(())
}

/// The canned ACL a bucket's declaration states, in the spelling `CreateBucket$ACL` takes, or
/// `None` for a declaration that states none — which leaves the bucket on the ACL a create
/// gives it, the owner's own `FULL_CONTROL` grant.
///
/// A value this type's schema does not state is not translated: the pre-deployment validation
/// holds the declaration to that schema's set before anything is provisioned
/// ([`crate::state::property_validation::enum_properties`]), and a value that got here anyway
/// (a deployment that disabled the validations) is left to Amazon S3's own deserializer, which
/// is what judges the ACL it was asked for.
pub(in crate::state) fn declared_canned_acl(
    properties: &Value,
) -> Option<::aws_sdk_s3::types::BucketCannedAcl> {
    use ::aws_sdk_s3::types::BucketCannedAcl;

    let declared = declared_text(properties, ACCESS_CONTROL)?;
    let spelled = CANNED_ACL_WIRE_SPELLINGS
        .iter()
        .find(|(template, _)| *template == declared)
        .map_or(declared.as_str(), |(_, wire)| *wire);
    Some(BucketCannedAcl::from(spelled))
}

/// The NAMESPACE a bucket's declaration asks its name to be allocated from, as
/// `CreateBucket$BucketNamespace` takes it, or `None` for a declaration that asks for none —
/// which leaves the name in the shared global namespace every bucket's name was in before that
/// member existed.
///
/// The create is the only call that takes it: a bucket's name is allocated once, when the
/// bucket is made ([`crate::state::template::account_regional_name_suffix`] is what the name
/// itself is then built by), which is why no update applies this property.
pub(in crate::state) fn declared_bucket_namespace(
    properties: &Value,
) -> Option<::aws_sdk_s3::types::BucketNamespace> {
    use ::aws_sdk_s3::types::BucketNamespace;

    let declared = declared_text(
        properties,
        crate::state::template::BUCKET_NAMESPACE_PROPERTY,
    )?;
    Some(BucketNamespace::from(declared.as_str()))
}

/// The Object Ownership a bucket's declaration asks for, as `CreateBucket$ObjectOwnership`/// takes it, or `None` for a declaration whose `OwnershipControls` states none.
///
/// The setting is the LAST rule's, which is the rule `PutBucketOwnershipControls` leaves in
/// force for a payload stating several — one reading of that container for the call that puts it
/// on an existing bucket ([`super::declared_ownership_controls`]) and for the create that brings
/// the bucket into being carrying it, so one declaration cannot mean two things.
pub(in crate::state) fn declared_object_ownership(
    properties: &Value,
) -> Option<::aws_sdk_s3::types::ObjectOwnership> {
    use ::aws_sdk_s3::types::ObjectOwnership;

    let stated = properties
        .get(super::OWNERSHIP_CONTROLS)?
        .get("Rules")?
        .as_array()?
        .iter()
        .filter_map(|rule| declared_text(rule, "ObjectOwnership"))
        .next_back()?;
    Some(ObjectOwnership::from(stated.as_str()))
}

/// The whole `ObjectLockConfiguration` a bucket's declaration states, as the
/// `PutObjectLockConfiguration` request Amazon S3 takes — `None` for a declaration that states
/// none, which leaves the bucket with no configuration to report.
///
/// The template's spelling is the API's: the container states `ObjectLockEnabled` and one
/// `Rule`, whose `DefaultRetention` names the `Mode` and either the `Days` or the `Years` the
/// retention runs for (`smithy_query(query="shape", shape="ObjectLockConfiguration")` of the
/// `s3` model publishes exactly those members). Every value travels as the template wrote it, so
/// that service's own deserializer and handler are what judge it — including a rule that states
/// both units, which the API refuses.
pub(in crate::state) fn declared_object_lock_configuration(
    properties: &Value,
) -> Result<Option<::aws_sdk_s3::types::ObjectLockConfiguration>, Refusal> {
    use ::aws_sdk_s3::types::{
        DefaultRetention, ObjectLockConfiguration, ObjectLockEnabled, ObjectLockRetentionMode,
        ObjectLockRule,
    };

    let Some(declared) = properties.get(OBJECT_LOCK_CONFIGURATION) else {
        return Ok(None);
    };
    let retention = declared
        .get("Rule")
        .and_then(|rule| rule.get("DefaultRetention"))
        .map(|stated| {
            DefaultRetention::builder()
                .set_mode(
                    declared_text(stated, "Mode")
                        .map(|mode| ObjectLockRetentionMode::from(mode.as_str())),
                )
                .set_days(whole_number(stated.get("Days")))
                .set_years(whole_number(stated.get("Years")))
                .build()
        });
    Ok(Some(
        ObjectLockConfiguration::builder()
            .set_object_lock_enabled(
                declared_text(declared, OBJECT_LOCK_ENABLED)
                    .map(|enabled| ObjectLockEnabled::from(enabled.as_str())),
            )
            .set_rule(retention.map(|retention| {
                ObjectLockRule::builder()
                    .default_retention(retention)
                    .build()
            }))
            .build(),
    ))
}

/// The ABAC status a bucket's declaration asks for, or `None` for a declaration that asks for
/// none — which leaves the bucket on the status a create gives it, ABAC disabled.
///
/// The property is read in either spelling a template gives it: the CONTAINER the API takes,
/// whose `Status` member carries the value, and the status itself for a declaration that states
/// the scalar — the same accommodation this type's property document needs for a list beside its
/// singular ([`super::declared_entries`]).
pub(in crate::state) fn declared_abac_status(properties: &Value) -> Option<String> {
    let declared = properties.get(ABAC_STATUS)?;
    declared_text(declared, ABAC_STATUS_MEMBER).or_else(|| declared_text(properties, ABAC_STATUS))
}

/// `PutBucketAbac` on `bucket`, carrying `status` as the payload that call takes.
///
/// Made over the REST-XML wire rather than through the SDK client the rest of this type's
/// sub-resources use: `PutBucketAbac` is an operation of Amazon S3's own model
/// (`PUT /{Bucket}?abac`, the status as its `@httpPayload`) that the vendored SDK does not
/// publish a method for, so the request is written here on the binding that model declares and
/// signed and routed by the one in-process caller this crate makes such calls through.
pub(in crate::state) async fn put_bucket_abac(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
    status: &str,
) -> Result<(), Refusal> {    let body = format!(
        "<{ABAC_STATUS}>{}</{ABAC_STATUS}>",
        xml_leaf(ABAC_STATUS_MEMBER, status)
    );
    call_rest_xml_named(
        ctx,
        S3_SIGNING_NAME,
        region,
        Some("PutBucketAbac"),
        "PUT",
        &format!("/{bucket}?abac"),
        Some(&body),
        &[],
        &[],
    )
    .await
    .map(|_| ())
}
