// SPDX-License-Identifier: CC0-1.0

//! The READ MODEL of an `AWS::S3::Bucket`: what a read of the deployed bucket reports about it,
//! in the spelling that type's own property document uses.
//!
//! This is the half of the provider a resource READ and a drift check are answered from — "only
//! resource properties explicitly defined in the stack template are checked for drift", against
//! what this reports — so what it carries decides what a client can discover about a deployed
//! bucket and what a comparison can reach a verdict on.
//!
//! What it reports:
//!
//! * the bucket's own IDENTITY and the read-only attribute built on it: `BucketName`, which is
//!   what `Ref` returns for this type, and `Arn`, which an Amazon S3 bucket ARN carries with
//!   neither a region nor an account id. Both come from the bucket the deployment really
//!   created rather than from anything the declaration wrote, which is why a template that
//!   writes an `Arn` of its own is answered with the created bucket's;
//! * each sub-resource configuration Amazon S3 publishes a read for, under the property name the
//!   TEMPLATE spells it with and in the shape that property has: the `VersioningConfiguration`
//!   and the `LifecycleConfiguration`, whose rules the API nests under a `Filter` where the
//!   template spells the same scope FLAT ([`reported_lifecycle_rule`] is the inverse of the
//!   create's own translation).
//!
//! A read the owning service refuses leaves the bucket reported as existing with that property
//! absent rather than failing the whole detection, and a property this does not read is outside
//! the comparison rather than reported as changed.
//!
//! What it does NOT report is what the type's schema marks WRITE-ONLY — the canned ACL, the
//! namespace, and the members of a lifecycle rule Amazon S3 answers under another name or not at
//! all. Those are stated by a declaration and read back by nothing, which is why the comparison
//! leaves them out as well ([`crate::state::drift`] holds that catalogue).

use super::*;

/// The property an `AWS::S3::Bucket`'s read model reports the bucket's own name under, and the
/// read-only attribute built on it.
const BUCKET_NAME: &str = "BucketName";
const ARN: &str = "Arn";

/// The bucket's configuration as Amazon S3 reports it, for a resource read and for drift
/// detection; `None` for a bucket Amazon S3 no longer holds, which was deleted.
pub(in crate::state) async fn describe_bucket(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let client = s3_client(ctx, region);
    if let Err(error) = client
        .head_bucket()
        .bucket(physical_resource_id)
        .send()
        .await
    {
        let refusal = s3_refusal_of(&error);
        if refusal.code == BUCKET_NOT_FOUND || refusal.code == NO_SUCH_BUCKET {
            return Ok(None);
        }
        return Err(refusal);
    }
    let mut actual = Map::new();
    // The bucket that answered the read: its name is the resource's own identity — "Ref returns
    // the bucket name" — and its ARN the read-only attribute built on that name, which is the
    // one form an Amazon S3 bucket ARN takes.
    actual.insert(
        BUCKET_NAME.to_string(),
        Value::String(physical_resource_id.to_string()),
    );
    actual.insert(
        ARN.to_string(),
        Value::String(bucket_arn(physical_resource_id)),
    );
    if let Ok(versioning) = client
        .get_bucket_versioning()
        .bucket(physical_resource_id)
        .send()
        .await
    {
        if let Some(status) = versioning.status() {
            actual.insert(
                "VersioningConfiguration".to_string(),
                serde_json::json!({ "Status": status.as_str() }),
            );
        }
    }
    // "GetBucketLifecycleConfiguration — returns the lifecycle configuration information set on
    // the bucket": the rules in force, reported under the template's own property name and in
    // its own flat spelling. A bucket with no configuration is answered with the refusal that
    // says so, which leaves the property out rather than reporting an empty rule set.
    if let Ok(lifecycle) = client
        .get_bucket_lifecycle_configuration()
        .bucket(physical_resource_id)
        .send()
        .await
    {
        let mut configuration = Map::new();
        configuration.insert(
            crate::state::property_validation::enum_properties::S3_LIFECYCLE_RULES.to_string(),
            Value::Array(
                lifecycle
                    .rules()
                    .iter()
                    .map(reported_lifecycle_rule)
                    .collect(),
            ),
        );
        if let Some(minimum) = lifecycle.transition_default_minimum_object_size() {
            configuration.insert(
                "TransitionDefaultMinimumObjectSize".to_string(),
                Value::String(minimum.as_str().to_string()),
            );
        }
        actual.insert(
            LIFECYCLE_CONFIGURATION.to_string(),
            Value::Object(configuration),
        );
    }
    Ok(Some(Value::Object(actual)))
}

/// The ARN of the bucket named `bucket`: an Amazon S3 bucket ARN carries neither a region nor an
/// account id, which is the form that type's "Return values" section publishes for its `Arn`.
///
/// The ONE spelling of that form in this crate ([`super::s3_bucket_arn`]), shared with the
/// naming rule that resolves an `Fn::GetAtt` of it before the bucket exists, so the attribute a
/// stack publishes and the value a read reports cannot differ.
fn bucket_arn(bucket: &str) -> String {
    s3_bucket_arn(bucket)
}

/// One lifecycle rule Amazon S3 reports, in the spelling an `AWS::S3::Bucket`'s own
/// `LifecycleConfiguration` gives it.
///
/// The inverse of the create's translation ([`super::lifecycle_rule_filter`] and the readings
/// beside it): the API nests a rule's object scope under a `Filter` — directly, or inside the
/// `And` conjunction — and carries its expiry and its transitions in containers, where the
/// template spells the scope and the expiry FLAT and names the day counts
/// `ExpirationInDays`/`TransitionInDays`. So a rule reads back as the property document that
/// would have declared it, which is what a drift comparison holds the declaration against.
///
/// A member the API does not report is absent here, and so is every member the type's schema
/// marks WRITE-ONLY: the TRANSITIONS a rule states — the lists and the singular members alike —
/// and its delete-marker expiry are stated by a declaration and reported by no read, which is
/// why a drift report leaves them out of the declared side as well
/// ([`crate::state::template::readable_properties`] holds that catalogue).
fn reported_lifecycle_rule(rule: &::aws_sdk_s3::types::LifecycleRule) -> Value {
    let mut reported = Map::new();
    if let Some(id) = rule.id() {
        reported.insert("Id".to_string(), Value::String(id.to_string()));
    }
    reported.insert(
        "Status".to_string(),
        Value::String(rule.status().as_str().to_string()),
    );
    reported_scope(rule.filter(), &mut reported);
    if let Some(expiration) = rule.expiration() {
        if let Some(days) = expiration.days() {
            reported.insert("ExpirationInDays".to_string(), Value::from(days));
        }
        if let Some(date) = expiration.date() {
            reported.insert(
                "ExpirationDate".to_string(),
                Value::String(reported_instant(date)),
            );
        }
    }
    if let Some(expiration) = rule.noncurrent_version_expiration() {
        let mut stated = Map::new();
        if let Some(days) = expiration.noncurrent_days() {
            stated.insert("NoncurrentDays".to_string(), Value::from(days));
        }
        if let Some(newer) = expiration.newer_noncurrent_versions() {
            stated.insert("NewerNoncurrentVersions".to_string(), Value::from(newer));
        }
        reported.insert(
            "NoncurrentVersionExpiration".to_string(),
            Value::Object(stated),
        );
    }
    if let Some(abort) = rule.abort_incomplete_multipart_upload() {
        if let Some(days) = abort.days_after_initiation() {
            reported.insert(
                "AbortIncompleteMultipartUpload".to_string(),
                serde_json::json!({ "DaysAfterInitiation": days }),
            );
        }
    }
    Value::Object(reported)
}

/// One instant an Amazon S3 read reported, in the spelling CloudFormation publishes an instant
/// in: the ONE rendering of that rule this crate holds ([`published_instant`]), applied to the
/// instant as the SDK's own serializer writes it.
fn reported_instant(instant: &::aws_smithy_types::DateTime) -> String {
    published_instant(
        &instant
            .fmt(::aws_smithy_types::date_time::Format::DateTime)
            .unwrap_or_default(),
    )
}

/// The object scope one reported rule carries, written into `reported` as the FLAT members an
/// `AWS::S3::Bucket`'s own rule states them as.
///
/// A `Filter` carries exactly one predicate or the `And` conjunction of several, and every
/// predicate of either form is one of the four flat members a declaration states — so both forms
/// are read into the same members, which is what makes the read model comparable with the
/// declaration whichever shape the API answered in.
fn reported_scope(
    filter: Option<&::aws_sdk_s3::types::LifecycleRuleFilter>,
    reported: &mut Map<String, Value>,
) {
    let Some(filter) = filter else {
        return;
    };
    let (prefix, tags, greater_than, less_than) = match filter.and() {
        Some(conjunction) => (
            conjunction.prefix(),
            conjunction.tags(),
            conjunction.object_size_greater_than(),
            conjunction.object_size_less_than(),
        ),
        None => (
            filter.prefix(),
            filter.tag().map(::std::slice::from_ref).unwrap_or_default(),
            filter.object_size_greater_than(),
            filter.object_size_less_than(),
        ),
    };
    if let Some(prefix) = prefix {
        reported.insert("Prefix".to_string(), Value::String(prefix.to_string()));
    }
    if !tags.is_empty() {
        reported.insert(
            "TagFilters".to_string(),
            Value::Array(
                tags.iter()
                    .map(|tag| serde_json::json!({"Key": tag.key(), "Value": tag.value()}))
                    .collect(),
            ),
        );
    }
    if let Some(bound) = greater_than {
        reported.insert(
            crate::state::property_validation::bounded_properties::S3_OBJECT_SIZE_GREATER_THAN
                .to_string(),
            Value::from(bound),
        );
    }
    if let Some(bound) = less_than {
        reported.insert(
            crate::state::property_validation::bounded_properties::S3_OBJECT_SIZE_LESS_THAN
                .to_string(),
            Value::from(bound),
        );
    }
}
