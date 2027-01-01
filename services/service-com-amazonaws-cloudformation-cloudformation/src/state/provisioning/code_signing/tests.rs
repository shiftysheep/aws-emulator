// SPDX-License-Identifier: CC0-1.0

//! What this module's arms map, held to the two owning APIs' own contracts.

use super::*;

/// One declaration as a stored resource, for the rows below.
fn resource(resource_type: &str, physical: &str, properties: Value) -> StoredResource {
    StoredResource {
        logical_id: "Signing".to_string(),
        resource_type: resource_type.to_string(),
        physical_resource_id: physical.to_string(),
        attributes: BTreeMap::new(),
        metadata: None,
        properties,
        materialised: false,
        deletion_policy: None,
        update_replace_policy: None,
    }
}

/// Each type is resolved to its own kind by the type a template declares, and no other type is
/// one of them.
#[test]
fn each_type_resolves_to_its_own_kind() {
    // (the declared type, the kind it is)
    let rows: &[(&str, Option<Kind>)] = &[
        (SIGNER_SIGNING_PROFILE, Some(Kind::SigningProfile)),
        (LAMBDA_CODE_SIGNING_CONFIG, Some(Kind::CodeSigningConfig)),
        ("AWS::Signer::ProfilePermission", None),
        ("AWS::Lambda::Function", None),
        ("AWS::Signer::SigningProfiles", None),
        ("", None),
    ];
    for (resource_type, expected) in rows {
        let resolved = kind_of(resource_type);
        assert_eq!(
            resolved, *expected,
            "case {resource_type:?}: expected {expected:?}, got {resolved:?}"
        );
    }
}

/// RULE: a property the type declares as an INPUT travels to the owning API's own member — the
/// same name with its initial character lower-cased — read as the type that model declares it
/// as, whatever form the template wrote the value in.
#[test]
fn the_profile_create_carries_the_declared_platform_and_validity_period() {
    // (case, the declared properties, the body `PutSigningProfile` is asked for)
    let rows: &[(&str, Value, Value)] = &[
        (
            "a platform alone",
            serde_json::json!({ "PlatformId": "AWSLambda-SHA384-ECDSA" }),
            serde_json::json!({ "platformId": "AWSLambda-SHA384-ECDSA" }),
        ),
        (
            "a validity period stated as the numbers the model types",
            serde_json::json!({
                "PlatformId": "AWSLambda-SHA384-ECDSA",
                "SignatureValidityPeriod": { "Type": "DAYS", "Value": 7 }
            }),
            serde_json::json!({
                "platformId": "AWSLambda-SHA384-ECDSA",
                "signatureValidityPeriod": { "type": "DAYS", "value": 7 }
            }),
        ),
        (
            "a validity period whose value the template QUOTED, which the model types as an \
             integer",
            serde_json::json!({
                "PlatformId": "AmazonFreeRTOS-Default",
                "SignatureValidityPeriod": { "Type": "MONTHS", "Value": "135" }
            }),
            serde_json::json!({
                "platformId": "AmazonFreeRTOS-Default",
                "signatureValidityPeriod": { "type": "MONTHS", "value": 135 }
            }),
        ),
        (
            "tags only, which travel as the create's own map rather than as a body member here",
            serde_json::json!({ "Tags": [{ "Key": "Owner", "Value": "platform" }] }),
            serde_json::json!({}),
        ),
        (
            "a declared name, which ADDRESSES the create rather than travelling in its body",
            serde_json::json!({
                "ProfileName": "a_declared_profile",
                "PlatformId": "AWSLambda-SHA384-ECDSA"
            }),
            serde_json::json!({ "platformId": "AWSLambda-SHA384-ECDSA" }),
        ),
    ];
    for (case, properties, expected) in rows {
        let built = Value::Object(profile_members(properties));
        assert_eq!(
            &built, expected,
            "case {case:?}: expected the create body {expected}, got {built}"
        );
    }
}

/// One row of the profile-attribute table: the case, the name the profile was created under, the
/// answer AWS Signer gave, and the attributes the resource then publishes.
type ProfileAttributeRow<'a> = (&'a str, &'a str, Value, &'a [(&'a str, &'a str)]);

/// One row of the configuration-attribute table: the same without a name, a configuration being
/// named by nothing.
type ConfigAttributeRow<'a> = (&'a str, Value, &'a [(&'a str, &'a str)]);

/// RULE: every value the OWNING service assigns the resource is published under the name the
/// type's "Return values" section gives it, read off that service's own answer — and a value it
/// reported none of is published as nothing rather than invented.
#[test]
fn the_published_attributes_are_the_owning_services_own_answer() {
    let arn = "arn:aws:signer:us-east-1:000000000000:/signing-profiles/stack_Profile_ABCDEF";
    // (case, the name the profile was created under, the answer, the attributes published)
    let rows: &[ProfileAttributeRow<'_>] = &[
        (
            "every member the create answers",
            "stack_Profile_ABCDEF",
            serde_json::json!({
                "arn": arn,
                "profileVersion": "ABCDEFGHIJ",
                "profileVersionArn": format!("{arn}/ABCDEFGHIJ"),
            }),
            &[
                ("Arn", arn),
                ("ProfileName", "stack_Profile_ABCDEF"),
                ("ProfileVersion", "ABCDEFGHIJ"),
                (
                    "ProfileVersionArn",
                    "arn:aws:signer:us-east-1:000000000000:/signing-profiles/\
                     stack_Profile_ABCDEF/ABCDEFGHIJ",
                ),
            ],
        ),
        (
            "an answer carrying an empty version, which names no version at all",
            "other_Profile_123456",
            serde_json::json!({ "arn": arn, "profileVersion": "" }),
            &[("Arn", arn), ("ProfileName", "other_Profile_123456")],
        ),
        (
            "an answer with no members at all",
            "bare_Profile_000000",
            serde_json::json!({}),
            &[("ProfileName", "bare_Profile_000000")],
        ),
    ];
    for (case, name, answered, expected) in rows {
        let published = profile_attributes(name, answered);
        let wanted: BTreeMap<String, String> = expected
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            published, wanted,
            "case {case:?}: expected {wanted:?}, got {published:?}"
        );
    }
}

/// The same rule for the code signing configuration: the id and the ARN AWS Lambda minted, read
/// out of the `CodeSigningConfig` structure its answer carries.
#[test]
fn the_configurations_attributes_are_read_out_of_its_own_structure() {
    let arn = "arn:aws:lambda:us-east-1:000000000000:code-signing-config:csc-0123456789abcdefg";
    // (case, the answer, the attributes published)
    let rows: &[ConfigAttributeRow<'_>] = &[
        (
            "the configuration the create answers with",
            serde_json::json!({
                "CodeSigningConfig": {
                    "CodeSigningConfigId": "csc-0123456789abcdefg",
                    "CodeSigningConfigArn": arn,
                    "AllowedPublishers": { "SigningProfileVersionArns": ["arn:aws:signer:x"] },
                }
            }),
            &[
                ("CodeSigningConfigArn", arn),
                ("CodeSigningConfigId", "csc-0123456789abcdefg"),
            ],
        ),
        (
            "an answer carrying no configuration at all",
            serde_json::json!({}),
            &[],
        ),
    ];
    for (case, answered, expected) in rows {
        let published = code_signing_config_attributes(answered);
        let wanted: BTreeMap<String, String> = expected
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            published, wanted,
            "case {case:?}: expected {wanted:?}, got {published:?}"
        );
    }
}

/// RULE: a resource is addressed by the identifier the owning service answers it under, so the
/// delete reads the profile NAME out of the ARN the stack published — and an identifier that is
/// no profile's ARN addresses nothing.
#[test]
fn the_profile_name_is_read_out_of_the_published_arn() {
    // (case, the identifier, the profile name it addresses)
    let rows: &[(&str, &str, Option<&str>)] = &[
        (
            "a signing profile ARN",
            "arn:aws:signer:us-east-1:000000000000:/signing-profiles/stack_Profile_ABCDEF",
            Some("stack_Profile_ABCDEF"),
        ),
        (
            "the same ARN in another partition and Region",
            "arn:aws-us-gov:signer:us-gov-west-1:123456789012:/signing-profiles/p_2",
            Some("p_2"),
        ),
        (
            "a profile VERSION ARN, which names a version rather than the profile",
            "arn:aws:signer:us-east-1:000000000000:/signing-profiles/p_2/ABCDEFGHIJ",
            None,
        ),
        (
            "an ARN with no name after the path",
            "arn:aws:signer:us-east-1:000000000000:/signing-profiles/",
            None,
        ),
        ("a bare name", "stack_Profile_ABCDEF", None),
        ("nothing at all", "", None),
    ];
    for (case, identifier, expected) in rows {
        let named = profile_name_of(identifier);
        assert_eq!(
            named.as_deref(),
            *expected,
            "case {case:?}: expected {expected:?}, got {named:?}"
        );
    }
}

/// A declared property neither arm applies is REFUSED by name rather than dropped, at the top
/// level and inside the validity period alike; every property the type publishes is applied.
#[test]
fn an_unapplied_property_is_refused_by_name() {
    // (case, the kind, the declaration, whether it is refused)
    let rows: &[(&str, Kind, Value, bool)] = &[
        (
            "every published property of the profile",
            Kind::SigningProfile,
            serde_json::json!({
                "ProfileName": "a_declared_profile",
                "PlatformId": "AWSLambda-SHA384-ECDSA",
                "SignatureValidityPeriod": { "Type": "DAYS", "Value": 7 },
                "Tags": [{ "Key": "Owner", "Value": "platform" }]
            }),
            false,
        ),
        (
            "a property the profile does not publish",
            Kind::SigningProfile,
            serde_json::json!({ "PlatformId": "AWSLambda-SHA384-ECDSA", "Overrides": {} }),
            true,
        ),
        (
            "a member the validity period does not publish",
            Kind::SigningProfile,
            serde_json::json!({
                "PlatformId": "AWSLambda-SHA384-ECDSA",
                "SignatureValidityPeriod": { "Type": "DAYS", "Value": 7, "Unit": "DAYS" }
            }),
            true,
        ),
        (
            "every published property of the configuration",
            Kind::CodeSigningConfig,
            serde_json::json!({
                "AllowedPublishers": { "SigningProfileVersionArns": ["arn:aws:signer:x"] },
                "CodeSigningPolicies": { "UntrustedArtifactOnDeployment": "Enforce" },
                "Description": "a configuration",
                "Tags": [{ "Key": "Owner", "Value": "platform" }]
            }),
            false,
        ),
        (
            "a property the configuration does not publish",
            Kind::CodeSigningConfig,
            serde_json::json!({
                "AllowedPublishers": { "SigningProfileVersionArns": ["arn:aws:signer:x"] },
                "CodeSigningConfigId": "csc-0123456789abcdefg"
            }),
            true,
        ),
    ];
    for (case, kind, properties, refused) in rows {
        let answer = refuse_unapplied_properties(*kind, properties, "AWS::A::B");
        assert_eq!(
            answer.is_err(),
            *refused,
            "case {case:?}: expected refused={refused}, got {answer:?}"
        );
    }
}

/// Every member either create sends is a property its type publishes, and every published
/// property is either a body member or carried in a form of its own.
#[test]
fn every_sent_member_is_a_published_property() {
    for member in CODE_SIGNING_CONFIG_MEMBERS {
        assert!(
            CODE_SIGNING_CONFIG_PROPERTIES.contains(member),
            "case {member:?}: expected the sent member to be a published property of \
             {LAMBDA_CODE_SIGNING_CONFIG}, got none"
        );
    }
    for property in CODE_SIGNING_CONFIG_PROPERTIES {
        let placed =
            CODE_SIGNING_CONFIG_MEMBERS.contains(property) || *property == TAGS_PROPERTY;
        assert!(
            placed,
            "case {property:?}: expected the property to be a body member or the tag set, got \
             neither"
        );
    }
    for property in PROFILE_CREATE_ONLY_PROPERTIES {
        assert!(
            PROFILE_PROPERTIES.contains(property),
            "case {property:?}: expected the create-only property to be a published property of \
             {SIGNER_SIGNING_PROFILE}, got none"
        );
    }
    // A value the owning service assigns is no input, so no published property may name one.
    for attribute in PROFILE_ATTRIBUTES {
        assert!(
            !PROFILE_PROPERTIES.contains(attribute),
            "case {attribute:?}: expected an assigned value to be no input of \
             {SIGNER_SIGNING_PROFILE}, it is one"
        );
    }
    for attribute in CODE_SIGNING_CONFIG_ATTRIBUTES {
        assert!(
            !CODE_SIGNING_CONFIG_PROPERTIES.contains(attribute),
            "case {attribute:?}: expected an assigned value to be no input of \
             {LAMBDA_CODE_SIGNING_CONFIG}, it is one"
        );
    }
}

/// RULE: a provider validates the MODEL it was handed against its type's schema before it calls
/// the owning service, and a value outside the SPELLING that schema publishes for the instance it
/// constrains fails the resource with the validator's own sentence, at the JSON POINTER of that
/// instance — a list item's pointer carrying the item's own index.
///
/// The rows span what the rule generalises over: which item of the list is outside the spelling,
/// how many items the list carries, the forms a value outside it takes, and a declaration whose
/// items the spelling admits — which is not refused here at all, so the refusal is selective
/// rather than a refusal of the type.
#[test]
fn a_publisher_outside_the_published_spelling_fails_the_resource() {
    let valid = "arn:aws:signer:us-east-1:000000000000:/signing-profiles/p_1/ABCDEFGHIJ";
    // (case, the declared publisher list, the pointer the refusal names)
    let rows: &[(&str, Value, Option<&str>)] = &[
        (
            "the one item is no ARN at all",
            serde_json::json!(["not-an-arn-p_1"]),
            Some("#/AllowedPublishers/SigningProfileVersionArns/0"),
        ),
        (
            "the SECOND item is the one outside the spelling",
            serde_json::json!([valid, "not-an-arn-p_2"]),
            Some("#/AllowedPublishers/SigningProfileVersionArns/1"),
        ),
        (
            "an item that opens as an ARN but carries too few segments",
            serde_json::json!(["arn:aws:signer"]),
            Some("#/AllowedPublishers/SigningProfileVersionArns/0"),
        ),
        (
            "an empty item",
            serde_json::json!([""]),
            Some("#/AllowedPublishers/SigningProfileVersionArns/0"),
        ),
        (
            "an item naming another service's resource, which the spelling admits",
            serde_json::json!(["arn:aws:lambda:us-east-1:000000000000:function:f"]),
            None,
        ),
        (
            "two items the spelling admits",
            serde_json::json!([valid, "arn:aws-cn:signer:cn-north-1:000000000000:/x/Y"]),
            None,
        ),
    ];
    // The property and the member the pointers above name, as the type spells them.
    assert_eq!(ALLOWED_PUBLISHERS_PROPERTY, "AllowedPublishers");
    assert_eq!(SIGNING_PROFILE_VERSION_ARNS_MEMBER, "SigningProfileVersionArns");
    for (case, publishers, pointer) in rows {
        let properties = serde_json::json!({
            "AllowedPublishers": { "SigningProfileVersionArns": publishers.clone() },
            "CodeSigningPolicies": { "UntrustedArtifactOnDeployment": "Enforce" },
        });
        let refused =
            super::super::model_validation::refusal(LAMBDA_CODE_SIGNING_CONFIG, &properties);
        match pointer {
            Some(pointer) => {
                let refusal = refused.unwrap_or_else(|| {
                    panic!("case {case:?}: expected the model-validation refusal, got none")
                });
                assert_eq!(
                    refusal.code, "InvalidRequest",
                    "case {case:?}: expected the InvalidRequest class, got {:?}",
                    refusal.code
                );
                let expected = format!(
                    "Model validation failed ({pointer}: failed validation constraint for \
                     keyword [pattern])"
                );
                assert_eq!(
                    refusal.message, expected,
                    "case {case:?}: expected {expected:?}, got {:?}",
                    refusal.message
                );
            }
            None => assert!(
                refused.is_none(),
                "case {case:?}: expected the declaration to pass model validation, got \
                 {refused:?}"
            ),
        }
    }
}

/// The profile is created under the identifier CloudFormation computed for the resource — the
/// name the declaration's own `ProfileName` asked for, or a generated one — and a resource with
/// none is failed rather than created under an invented name.
#[test]
fn the_profile_is_created_under_the_computed_identifier() {
    // (case, the computed identifier, the name the create addresses)
    let rows: &[(&str, &str, Option<&str>)] = &[
        (
            "the name the declaration asked for",
            "a_declared_profile",
            Some("a_declared_profile"),
        ),
        (
            "a generated name",
            "stack_Profile_ABCDEF",
            Some("stack_Profile_ABCDEF"),
        ),
        ("no identifier at all", "", None),
    ];
    for (case, physical, expected) in rows {
        let declared = resource(
            SIGNER_SIGNING_PROFILE,
            physical,
            serde_json::json!({
                "ProfileName": physical,
                "PlatformId": "AWSLambda-SHA384-ECDSA"
            }),
        );
        let named = profile_name(&declared);
        assert_eq!(
            named.as_deref().ok(),
            *expected,
            "case {case:?}: expected {expected:?}, got {named:?}"
        );
    }
}
