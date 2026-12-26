// SPDX-License-Identifier: CC0-1.0

//! The properties a resource type's schema marks WRITE-ONLY: inputs a create or an update
//! takes and no READ of the resource ever answers.
//!
//! A resource provider schema classifies a type's properties, and the ones it lists under
//! `writeOnlyProperties` travel one way only — a secret a service stores and never hands
//! back, a parameter's value, a setting that is applied rather than reported. They are
//! properties of the type, so a template states them and the create really carries them; what
//! a resource of the type does NOT have is an ATTRIBUTE of that name. "Fn::GetAtt returns the
//! value of an attribute from a resource in the template", and which attributes a resource has
//! is a property of its type's schema, so a read naming a write-only property can never
//! resolve — and CloudFormation refuses it in its OWN sentence for that
//! ([`super::write_only_attribute_reason`]: `Attribute '<name>' does not exist.`), which is not
//! the sentence it words for a name the schema does not carry at all
//! ([`super::unsupported_attribute_reason`]): the schema HAS this property, so what does not
//! exist is the attribute.
//!
//! A write-only classification also reaches INSIDE a property: a schema states a pointer per
//! write-only member, so a structure some of whose members travel one way only
//! (`/properties/Code/S3Bucket`) is a property of the type whose MEMBER is not readable. That
//! decides a second question, which is what a DRIFT report of such a resource says: "only
//! resource properties explicitly defined in the stack template are checked for drift", and a
//! write-only member is one no read of the resource can report, so it is no part of either
//! side of the comparison — neither of the actual property values nor of the expected ones. The
//! member is PROJECTED OUT of both documents ([`without_write_only_properties`]), leaving the
//! structure that carried it; a structure every member of which is write-only is therefore
//! reported as the empty document rather than as the values the template stated.
//!
//! That is what this module holds: one row per resource type whose schema's write-only
//! classification this emulator knows. A type with no row has none known, the same way every
//! other catalogue of a type's schema facts here is deliberately partial
//! ([`crate::state::property_validation`] says so in full).
//!
//! The rows are held to the catalogue of published return values beside them: a property named
//! here must NOT be one [`super::published_attribute_names`] publishes for the same type,
//! which `a_write_only_property_is_not_a_published_attribute` enforces — the two would
//! otherwise say opposite things about the same read. `AWS::SSM::Parameter`'s `Value` is
//! deliberately NOT a row for that reason: that type publishes `Type` and `Value` as its
//! `Fn::GetAtt` return values, so a read of either resolves and only the three members below
//! are write-only.

/// How the members of one write-only pointer are joined in a row of [`WRITE_ONLY_PROPERTIES`]:
/// the separator the schema's own pointers use, with the `/properties/` prefix dropped.
const POINTER_SEPARATOR: char = '/';

/// The resource type whose `Code` the rows below are about, as a template declares it.
const LAMBDA_FUNCTION: &str = "AWS::Lambda::Function";

/// One resource type and the properties its schema marks write-only.
#[derive(Debug, Clone, Copy)]
pub struct WriteOnlyProperties {
    /// The resource type the row is about, as a template declares it.
    pub resource_type: &'static str,
    /// Every property its schema lists under `writeOnlyProperties`, in the order that list
    /// publishes them — a nested member as the path to it under the property that carries it
    /// (`Code/S3Bucket`), which is the schema's own pointer with the `/properties/` prefix
    /// dropped, and a member of every element of a LIST with that list's own step in it
    /// (`LifecycleConfiguration/Rules/*/Transitions`).
    pub write_only: &'static [&'static str],
}

/// The types this emulator knows the WRITE-ONLY properties of.
///
/// Source for each row: the resource type's `writeOnlyProperties` pointers, with the
/// `/properties/` prefix of each dropped.
pub const WRITE_ONLY_PROPERTIES: &[WriteOnlyProperties] = &[
    // `AWS::SSM::Parameter`: the three members a put of a parameter carries that no read of one
    // reports back as a property of the resource — the sentence describing the parameter, the
    // pattern a value has to match and the tier it is stored in. The type's `Type` and `Value`
    // are NOT among them: they are the two properties of a parameter a read answers, which is
    // why they stay the attributes the type publishes
    // ([`super::published_attribute_names`]).
    WriteOnlyProperties {
        resource_type: super::SSM_PARAMETER,
        write_only: &["AllowedPattern", "Description", "Tier"],
    },
    // `AWS::SNS::Subscription`: the Region the topic a CROSS-REGION subscription extends lives
    // in. It is a member the `Subscribe` that creates the subscription is MADE AGAINST — "for
    // cross-region subscriptions, the region in which the topic resides" — and no read of a
    // subscription answers it: `GetSubscriptionAttributes` reports the topic's ARN, the
    // protocol, the endpoint and the subscription's attributes, and no Region of its own. The
    // type's own `Arn` is NOT among them: that is the identifier Amazon SNS minted, which the
    // resource reports as the ARN its `Ref` returns.
    WriteOnlyProperties {
        resource_type: super::SNS_SUBSCRIPTION,
        write_only: &["Region"],
    },
    // `AWS::SecretsManager::Secret`: the two forms a declaration states the secret's VALUE in —
    // the value itself, and the generation parameters the owning service draws one from. Neither
    // is reported by `DescribeSecret`, the call a read of a secret is made with: that answer
    // carries the secret's name, description, encryption key and version metadata and no value at
    // all, because a secret's value is answered only by that service's own `GetSecretValue`. The
    // type's `Id` is NOT among them: that is the ARN Secrets Manager minted, which is the one
    // attribute the type publishes ([`super::published_attribute_names`]).
    WriteOnlyProperties {
        resource_type: super::SECRETSMANAGER_SECRET,
        write_only: &["SecretString", "GenerateSecretString"],
    },
    // `AWS::Lambda::Function`: every member of `Code`, the deployment package the function is
    // created and updated FROM. A create carries the archive — by object, by image, or as the
    // source text a template states inline — and no read of a function answers any of those
    // members back: `GetFunctionConfiguration` reports the function's configuration and no code
    // location at all, and the `Code` of `GetFunction` is a pre-signed location AWS Lambda
    // minted for the package it holds rather than the bucket, key, version or text the
    // declaration stated. The property `Code` ITSELF is not among them — the type has it, and a
    // drift report of a function reports it as the document none of whose members can be read,
    // which is the empty one.
    WriteOnlyProperties {
        resource_type: LAMBDA_FUNCTION,
        write_only: &[
            "Code/ImageUri",
            "Code/S3Bucket",
            "Code/S3Key",
            "Code/S3ObjectVersion",
            "Code/SourceKMSKeyArn",
            "Code/ZipFile",
        ],
    },
    // `AWS::S3::Bucket`: the canned ACL the bucket is created with, the NAMESPACE its name is
    // allocated from, and the members of a LIFECYCLE RULE Amazon S3 answers under another name or
    // not at all. `GetBucketAcl` reports the GRANTS an ACL stands for rather than the canned name
    // that asked for them and `CreateBucket` is the only call that takes either the ACL or the
    // namespace, so no read of the bucket answers either; and
    // `GetBucketLifecycleConfiguration` answers a rule's transitions in the containers that
    // service nests them in, never the singular `Transition`/`NoncurrentVersionTransition`, the
    // flat `NoncurrentVersionExpirationInDays` or the delete-marker expiry a declaration may
    // state. The rule's own `Rules` list is stepped through by the pointer, since a member of a
    // rule is a member of each of them.
    WriteOnlyProperties {
        resource_type: super::S3_BUCKET,
        write_only: &[
            "AccessControl",
            "BucketNamespace",
            "LifecycleConfiguration/Rules/*/ExpiredObjectDeleteMarker",
            "LifecycleConfiguration/Rules/*/NoncurrentVersionExpirationInDays",
            "LifecycleConfiguration/Rules/*/NoncurrentVersionTransition",
            "LifecycleConfiguration/Rules/*/NoncurrentVersionTransitions",
            "LifecycleConfiguration/Rules/*/Transition",
            "LifecycleConfiguration/Rules/*/Transitions",
        ],
    },
];

/// The properties of `resource_type` its schema marks write-only
/// ([`WRITE_ONLY_PROPERTIES`]), and the empty set for a type with no row.
pub fn write_only_properties(resource_type: &str) -> &'static [&'static str] {
    WRITE_ONLY_PROPERTIES
        .iter()
        .find(|row| row.resource_type == resource_type)
        .map_or(&[], |row| row.write_only)
}

/// Whether `property` is one `resource_type`'s schema marks write-only — the question an
/// attribute READ asks: a write-only property is no attribute of the type, so a read naming
/// one can never resolve.
///
/// The question is about a PROPERTY of the type, so a row naming a nested member
/// (`Code/S3Bucket`) answers it for no attribute: what such a row says is that the member
/// inside that property is not readable, which is [`readable_properties`]'s question and not
/// this one — the property carrying it is still a property the type has.
pub fn is_write_only_property(resource_type: &str, property: &str) -> bool {
    write_only_properties(resource_type).contains(&property)
}

/// `properties` as a READ of the resource can report it: every member `resource_type`'s schema
/// marks write-only taken out, at whatever depth the row names it
/// ([`WRITE_ONLY_PROPERTIES`]) — and `properties` itself, untouched, for a type whose schema
/// marks none.
///
/// What a DRIFT report's two property documents are made of: a write-only member is one no read
/// of the resource answers, so it is no part of the actual configuration and is not reported as
/// part of the expected one either, and neither side of the comparison can differ in it.
///
/// The property CARRYING a write-only member stays, because that property is one the type has:
/// what is reported for it is the document of its readable members, which for a property every
/// member of which is write-only is the EMPTY one. That is what each side reports it as — a
/// read that answers none of its members is not the resource having no such property — so a
/// `Code` whose every member travels one way only reads as `{}` on both sides rather than as the
/// values the template stated on one and nothing at all on the other.
///
/// The walk descends only where a row names a member to descend to, so a document of a type
/// with no row costs nothing and no caller-supplied nesting drives it deeper than the longest
/// pointer this catalogue holds.
#[must_use]
pub fn readable_properties<'a>(
    resource_type: &str,
    properties: &'a ::serde_json::Value,
) -> ::std::borrow::Cow<'a, ::serde_json::Value> {
    let rows = write_only_properties(resource_type);
    if rows.is_empty() {
        return ::std::borrow::Cow::Borrowed(properties);
    }
    let mut projected = properties.clone();
    for pointer in rows {
        remove_at(&mut projected, pointer);
    }
    ::std::borrow::Cow::Owned(projected)
}

/// The pointer segment that steps THROUGH a list: the schema's own spelling for "every element
/// of this list", which is how a member of each rule of a rule set is named.
const EVERY_ELEMENT: &str = "*";

/// Take the member `pointer` names out of `document`, following the path one segment at a time.
///
/// A path whose last segment names no member leaves the document as it is. A path whose
/// CARRIER — the property a nested member lies under — the document does not carry is created as
/// the empty document: that property is one the type has, and a document carrying none of its
/// members is what a read able to report none of them reports it as. A carrier the document
/// carries as something that is no document at all is left exactly as it is.
///
/// A segment of [`EVERY_ELEMENT`] steps through a LIST instead: the rest of the pointer names a
/// member of each element of it. Nothing is created for a pointer that steps through one, at any
/// segment of it — a list states its own elements, so a document that carries no such list
/// carries no member the pointer could name and has nothing to report as unreadable.
fn remove_at(document: &mut ::serde_json::Value, pointer: &str) {
    let Some((segment, rest)) = pointer.split_once(POINTER_SEPARATOR) else {
        if let Some(members) = document.as_object_mut() {
            members.remove(pointer);
        }
        return;
    };
    if segment == EVERY_ELEMENT {
        if let Some(elements) = document.as_array_mut() {
            for element in elements {
                remove_at(element, rest);
            }
        }
        return;
    }
    let Some(members) = document.as_object_mut() else {
        return;
    };
    let steps_through_a_list = rest
        .split(POINTER_SEPARATOR)
        .any(|segment| segment == EVERY_ELEMENT);
    let next = match steps_through_a_list {
        true => members.get_mut(segment),
        false => Some(
            members
                .entry(segment.to_string())
                .or_insert_with(|| ::serde_json::Value::Object(::serde_json::Map::new())),
        ),
    };
    if let Some(next) = next {
        remove_at(next, rest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a property a type's schema marks write-only is not an attribute of that type, so
    /// the catalogue of published return values publishes none of them — the two catalogues
    /// cannot say opposite things about the same read.
    #[test]
    fn a_write_only_property_is_not_a_published_attribute() {
        for row in WRITE_ONLY_PROPERTIES {
            let published = super::super::published_attribute_names(row.resource_type);
            for property in row.write_only {
                assert!(
                    !published.contains(property),
                    "case {:?}: expected the write-only {property:?} to be no published \
                     attribute of the type, got {published:?}",
                    row.resource_type
                );
            }
        }
    }

    /// RULE: the lookup answers a type's own write-only set and the empty set for a type the
    /// catalogue holds no row for, whatever the property is called.
    ///
    /// The rows span what the rule generalises over: each write-only property of a type that
    /// has them, a property of the same type that is NOT write-only, and a property of another
    /// type spelled the same way.
    #[test]
    fn only_a_catalogued_type_reports_write_only_properties() {
        // (case, resource type, property, whether the schema marks it write-only).
        let rows: &[(&str, &str, &str, bool)] = &[
            (
                "the sentence describing the parameter",
                super::super::SSM_PARAMETER,
                "Description",
                true,
            ),
            (
                "the pattern a value has to match",
                super::super::SSM_PARAMETER,
                "AllowedPattern",
                true,
            ),
            (
                "the tier the parameter is stored in",
                super::super::SSM_PARAMETER,
                "Tier",
                true,
            ),
            (
                "the type a read of the parameter answers",
                super::super::SSM_PARAMETER,
                "Type",
                false,
            ),
            (
                "the value a read of the parameter answers",
                super::super::SSM_PARAMETER,
                "Value",
                false,
            ),
            (
                "the name the parameter is known by",
                super::super::SSM_PARAMETER,
                "Name",
                false,
            ),
            (
                "a property of a type the catalogue holds no row for",
                super::super::SQS_QUEUE,
                "Value",
                false,
            ),
            (
                "the Region a cross-region subscription's topic resides in",
                super::super::SNS_SUBSCRIPTION,
                "Region",
                true,
            ),
            (
                "the topic that same subscription extends, which a read answers",
                super::super::SNS_SUBSCRIPTION,
                "TopicArn",
                false,
            ),
            (
                "a Region property of a type the catalogue holds no row for",
                super::super::SNS_TOPIC,
                "Region",
                false,
            ),
            (
                "the value a declaration states for a secret",
                super::super::SECRETSMANAGER_SECRET,
                "SecretString",
                true,
            ),
            (
                "the generation the owning service draws that value from",
                super::super::SECRETSMANAGER_SECRET,
                "GenerateSecretString",
                true,
            ),
            (
                "the description of that same secret, which its read reports",
                super::super::SECRETSMANAGER_SECRET,
                "Description",
                false,
            ),
        ];
        for (case, resource_type, property, write_only) in rows {
            let actual = is_write_only_property(resource_type, property);
            assert_eq!(
                actual, *write_only,
                "case {case:?}: expected write-only={write_only}, got {actual}"
            );
        }
    }

    /// RULE: a member a type's schema marks write-only is taken out of a property document at
    /// whatever depth the schema names it, leaving the property that carried it — so a property
    /// every member of which is write-only reads as the empty document on either side, whether
    /// the document stated its members or none of them — and a document of a type the catalogue
    /// holds no row for is left exactly as it is.
    ///
    /// The rows span what the rule generalises over: which of the write-only members the
    /// document carries, how many of them, a top-level write-only property, a document that
    /// carries the carrier and none of its members (which is what the READ side carries), a type
    /// with no row, and a document that is no object at all.
    #[test]
    fn a_write_only_member_is_no_part_of_a_readable_property_document() {
        // (case, resource type, the document, the document the projection leaves).
        let rows: &[(&str, &str, ::serde_json::Value, ::serde_json::Value)] = &[
            (
                "a secret stating its value outright",
                super::super::SECRETSMANAGER_SECRET,
                ::serde_json::json!({"Name": "db", "SecretString": "s3cret"}),
                ::serde_json::json!({"Name": "db"}),
            ),
            (
                "a secret whose value the owning service generates",
                super::super::SECRETSMANAGER_SECRET,
                ::serde_json::json!({
                    "Description": "the credentials",
                    "GenerateSecretString": {"PasswordLength": 32},
                    "Tags": [{"Key": "owner", "Value": "platform"}]
                }),
                ::serde_json::json!({
                    "Description": "the credentials",
                    "Tags": [{"Key": "owner", "Value": "platform"}]
                }),
            ),
            (
                "a secret stating neither value form",
                super::super::SECRETSMANAGER_SECRET,
                ::serde_json::json!({"Name": "db", "KmsKeyId": "alias/aws/secretsmanager"}),
                ::serde_json::json!({"Name": "db", "KmsKeyId": "alias/aws/secretsmanager"}),
            ),
            (
                "a function whose code is an object location",
                LAMBDA_FUNCTION,
                ::serde_json::json!({
                    "FunctionName": "worker",
                    "Code": {"S3Bucket": "assets", "S3Key": "worker.zip"},
                }),
                ::serde_json::json!({"FunctionName": "worker", "Code": {}}),
            ),
            (
                "a function whose code is the source text a template states inline",
                LAMBDA_FUNCTION,
                ::serde_json::json!({
                    "Handler": "index.handler",
                    "Code": {"ZipFile": "def handler(event, context): pass\n"},
                }),
                ::serde_json::json!({"Handler": "index.handler", "Code": {}}),
            ),
            (
                "a function whose code is an image, versioned and keyed as well",
                LAMBDA_FUNCTION,
                ::serde_json::json!({
                    "Code": {
                        "ImageUri": "000000000000.dkr.ecr.us-east-1.amazonaws.com/app:1",
                        "S3Bucket": "assets",
                        "S3Key": "app.zip",
                        "S3ObjectVersion": "3",
                        "SourceKMSKeyArn":
                            "arn:aws:kms:us-east-1:000000000000:key/00000000-0000-0000-0000-000000000000",
                    },
                }),
                ::serde_json::json!({"Code": {}}),
            ),
            (
                "the configuration a read of a function answers, which carries no code at all",
                LAMBDA_FUNCTION,
                ::serde_json::json!({"FunctionName": "worker", "MemorySize": 512}),
                ::serde_json::json!({"FunctionName": "worker", "MemorySize": 512, "Code": {}}),
            ),
            (
                "a parameter whose own write-only properties are top-level ones",
                super::super::SSM_PARAMETER,
                ::serde_json::json!({
                    "Name": "p", "Type": "String", "Value": "v", "Description": "d",
                    "AllowedPattern": "^.*$", "Tier": "Standard",
                }),
                ::serde_json::json!({"Name": "p", "Type": "String", "Value": "v"}),
            ),
            (
                "a type the catalogue holds no row for",
                super::super::SQS_QUEUE,
                ::serde_json::json!({"QueueName": "q", "VisibilityTimeout": 30}),
                ::serde_json::json!({"QueueName": "q", "VisibilityTimeout": 30}),
            ),
            (
                "a declaration that states no property document at all",
                LAMBDA_FUNCTION,
                ::serde_json::Value::Null,
                ::serde_json::Value::Null,
            ),
        ];
        for (case, resource_type, document, expected) in rows {
            let projected = readable_properties(resource_type, document);
            assert_eq!(
                projected.as_ref(),
                expected,
                "case {case:?}: expected the projected document, got {projected:?}"
            );
        }
    }
}
