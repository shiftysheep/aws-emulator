// SPDX-License-Identifier: CC0-1.0

//! The two types a stack deploys CODE SIGNING with: `AWS::Signer::SigningProfile`, the signing
//! profile AWS Signer signs a code package under, and `AWS::Lambda::CodeSigningConfig`, the
//! configuration AWS Lambda trusts a set of those profiles through.
//!
//! This is the per-type half of provisioning for those types, reached through the same seam as
//! every other ([`super::Owner`]) and living in its own module for the reason
//! [`super::lambda_function`] records. Both are here because they are ONE deployment: the
//! configuration's allowed publishers are the signing profile VERSIONS the profile reports, so
//! a stack that declares them declares a chain, and the question each arm answers — which
//! service owns the resource, and what identity it reports for it — is one question asked of
//! two services.
//!
//! ## Why the resources are really created
//!
//! Everything a template publishes about either resource is the OWNING service's to assign: the
//! profile's version and the ARN that carries it are minted by `PutSigningProfile`, and the
//! configuration's `csc-` id and the ARN around it by `CreateCodeSigningConfig`. A stack that
//! reported them created while nothing created them publishes outputs with no value at all —
//! there is no identifier for `Ref` or `Fn::GetAtt` to resolve to — and a client that reads the
//! configuration ARN back through `lambda get-code-signing-config`, or the profile through
//! `signer get-signing-profile`, reaches nothing. Creating each where it belongs is what makes
//! those reads the owning service's own.
//!
//! ## The properties
//!
//! `AWS::Signer::SigningProfile` declares the NAME the profile is created under, the platform it
//! signs under, the validity period its signatures carry and its tags ([`PROFILE_PROPERTIES`]); its
//! ARN, version and version ARN are values AWS Signer assigns, so the type's schema marks those
//! three read-only ([`PROFILE_ATTRIBUTES`]). A declaration that names no profile is created under
//! the identifier CloudFormation computed for the resource, fitted to the spelling that service's
//! own `profileName` admits ([`crate::state::template::naming_rules`]).
//!
//! `AWS::Lambda::CodeSigningConfig` declares the publishers it trusts, the policy it enforces
//! on an untrusted artifact, its description and its tags ([`CODE_SIGNING_CONFIG_PROPERTIES`]) —
//! which are `CreateCodeSigningConfig`'s own members under the same names — while the id and the
//! ARN AWS Lambda mints are read-only ([`CODE_SIGNING_CONFIG_ATTRIBUTES`]).
//!
//! A declared property neither arm applies is REFUSED rather than dropped
//! ([`refuse_unapplied_properties`]): a resource reported created with less than its declaration
//! asked for is the shallow success these arms exist to avoid.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{
    applicable_tags, call_rest_json, modelled_declaration, percent_encoded, storable_tags, Created,
    ModelledScalar, Readiness, Refusal, Removal,
};
use crate::state::provisioner::tags_of;
use crate::state::StoredResource;

/// The resource types this module provisions.
///
/// Reached from the rest of this service's state because each type's own schema facts live
/// beside the arm that provisions it: the properties AWS assigns
/// ([`crate::state::template::read_only_properties`]), the ones a resource cannot take a new
/// value for ([`profile_create_only_properties`]), and the item constraint the configuration's
/// publishers are held to ([`super::model_validation`]).
pub(in crate::state) const SIGNER_SIGNING_PROFILE: &str = "AWS::Signer::SigningProfile";
/// See [`SIGNER_SIGNING_PROFILE`].
pub(in crate::state) const LAMBDA_CODE_SIGNING_CONFIG: &str = "AWS::Lambda::CodeSigningConfig";

/// The SigV4 signing names of the two services that own them, which is what routes each
/// in-process call to that service's own handlers (each model's `sigv4Name`/`endpointPrefix`,
/// `smithy_query(query="service_info")`). Both speak `restJson1`, so every call is a method and
/// a URI rather than an `X-Amz-Target`.
const SIGNER_SIGNING_NAME: &str = "signer";
/// See [`SIGNER_SIGNING_NAME`].
const LAMBDA_SIGNING_NAME: &str = "lambda";

/// The code AWS Signer answers a read or a cancel of a profile it does not hold with
/// (`GetSigningProfile`'s modelled `ResourceNotFoundException`, HTTP 404), and the code AWS
/// Lambda answers for a code signing configuration it does not hold
/// (`GetCodeSigningConfig`'s modelled `ResourceNotFoundException`, HTTP 404) — the same
/// spelling in both models, which is what says the service no longer holds the resource.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The code a refusal of this module's own carries for a declaration it cannot act on: the same
/// one every other per-type arm uses for a property this emulator does not apply.
const NOT_IMPLEMENTED: &str = "NotImplemented";

/// Which of the two types a declaration is, resolved once by [`kind_of`] so the arms below
/// branch on a value rather than on the type's spelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Kind {
    /// `AWS::Signer::SigningProfile`.
    SigningProfile,
    /// `AWS::Lambda::CodeSigningConfig`.
    CodeSigningConfig,
}

/// Which of the two types `resource_type` is, or `None` for any other type.
pub(in crate::state) fn kind_of(resource_type: &str) -> Option<Kind> {
    match resource_type {
        SIGNER_SIGNING_PROFILE => Some(Kind::SigningProfile),
        LAMBDA_CODE_SIGNING_CONFIG => Some(Kind::CodeSigningConfig),
        _ => None,
    }
}

/// The property carrying the CloudFormation tag list, which both creates take in a form of
/// their own (each owning model declares the member as a tag MAP — `TagMap` for AWS Signer,
/// `Tags` for AWS Lambda).
const TAGS_PROPERTY: &str = "Tags";

/// The properties `AWS::Signer::SigningProfile` declares as INPUTS: the name the profile is
/// created under, the platform it signs under, the validity period its signatures carry, and its
/// tags.
///
/// Source: the type's own property reference, read against `PutSigningProfile`'s member list
/// (`smithy_query(query="operation",operation="PutSigningProfile")`) — `profileName`,
/// `platformId` and `signatureValidityPeriod` are that call's own members, spelled with their
/// initial upper-cased, and the tags are its `tags` map.
const PROFILE_PROPERTIES: &[&str] = &[
    PLATFORM_ID_PROPERTY,
    PROFILE_NAME_PROPERTY,
    VALIDITY_PERIOD_PROPERTY,
    TAGS_PROPERTY,
];

/// The property naming the profile, which `PutSigningProfile` takes as the `profileName` that
/// ADDRESSES the call rather than in its body.
///
/// Reached from the rest of this service's state because the naming rules read the name a
/// declaration asks for through it ([`crate::state::template::declared_name_property`]): the
/// type's last segment is `SigningProfile`, so neither `SigningProfileName` nor `Name` finds it.
pub(in crate::state) const PROFILE_NAME_PROPERTY: &str = "ProfileName";

/// The property naming the signing platform, which is `PutSigningProfile`'s required
/// `platformId`.
const PLATFORM_ID_PROPERTY: &str = "PlatformId";
/// The property carrying the signature validity period, which is that call's own
/// `signatureValidityPeriod` structure.
const VALIDITY_PERIOD_PROPERTY: &str = "SignatureValidityPeriod";

/// The properties of `AWS::Signer::SigningProfile` the type's schema marks READ-ONLY: the three
/// values AWS Signer assigns to the profile it created, which no call of that service accepts as
/// an input.
///
/// Source: the type's "Return values" section — `Arn` "the Amazon Resource Name (ARN) of the
/// signing profile", `ProfileVersion` and `ProfileVersionArn` — against `PutSigningProfile`'s
/// answer, which carries `arn`, `profileVersion` and `profileVersionArn`. (`ProfileName` is NOT
/// one: it is the name the create ASKS FOR, which the type publishes as an attribute as well.)
pub(in crate::state) const PROFILE_ATTRIBUTES: &[&str] = &[
    ARN_ATTRIBUTE,
    PROFILE_VERSION_ATTRIBUTE,
    PROFILE_VERSION_ARN_ATTRIBUTE,
];

/// The names those values are published under, and the members AWS Signer answers them in
/// (`arn`, `profileVersion`, `profileVersionArn`) — beside the name the profile was created
/// under, which the type publishes as an attribute of its own and is this resource's own.
const ARN_ATTRIBUTE: &str = "Arn";
const PROFILE_NAME_ATTRIBUTE: &str = PROFILE_NAME_PROPERTY;
const PROFILE_VERSION_ATTRIBUTE: &str = "ProfileVersion";
const PROFILE_VERSION_ARN_ATTRIBUTE: &str = "ProfileVersionArn";
const ARN_MEMBER: &str = "arn";
const PROFILE_VERSION_MEMBER: &str = "profileVersion";
const PROFILE_VERSION_ARN_MEMBER: &str = "profileVersionArn";

/// The properties a signing profile cannot take a NEW VALUE for while it goes on existing, so a
/// declaration stating one of them differently asks for a DIFFERENT profile — which
/// CloudFormation replaces by creating one
/// ([`crate::state::template::replacement_properties`]).
///
/// Which is every property of the type but its tags: AWS Signer publishes no call that edits a
/// profile — `PutSigningProfile` under a name the endpoint already holds is refused rather than
/// changing the profile stored — so the name it was created under, the platform it signs under
/// and the validity period its signatures carry are all fixed when it is created.
pub(in crate::state) const PROFILE_CREATE_ONLY_PROPERTIES: &[&str] = &[
    PLATFORM_ID_PROPERTY,
    PROFILE_NAME_PROPERTY,
    VALIDITY_PERIOD_PROPERTY,
];

/// The properties `AWS::Lambda::CodeSigningConfig` declares as INPUTS, which are
/// `CreateCodeSigningConfig`'s own members spelled identically
/// (`smithy_query(query="operation",operation="CreateCodeSigningConfig")`).
const CODE_SIGNING_CONFIG_PROPERTIES: &[&str] = &[
    ALLOWED_PUBLISHERS_PROPERTY,
    CODE_SIGNING_POLICIES_PROPERTY,
    DESCRIPTION_PROPERTY,
    TAGS_PROPERTY,
];

/// The three of them that are the create's and the update's own BODY members, so a declared
/// value travels into the request as written.
const CODE_SIGNING_CONFIG_MEMBERS: &[&str] = &[
    ALLOWED_PUBLISHERS_PROPERTY,
    CODE_SIGNING_POLICIES_PROPERTY,
    DESCRIPTION_PROPERTY,
];

/// The property carrying the trusted publishers, whose `SigningProfileVersionArns` are the
/// signing profile versions the configuration admits a package signed by.
pub(in crate::state) const ALLOWED_PUBLISHERS_PROPERTY: &str = "AllowedPublishers";
/// The member of that property carrying the ARNs themselves.
pub(in crate::state) const SIGNING_PROFILE_VERSION_ARNS_MEMBER: &str = "SigningProfileVersionArns";
/// The property carrying the validation-failure policy, and the one carrying the description.
const CODE_SIGNING_POLICIES_PROPERTY: &str = "CodeSigningPolicies";
const DESCRIPTION_PROPERTY: &str = "Description";

/// The properties of `AWS::Lambda::CodeSigningConfig` the type's schema marks READ-ONLY: the two
/// values AWS Lambda assigns to the configuration it created.
///
/// Source: the type's "Return values" section — `CodeSigningConfigId` and `CodeSigningConfigArn`
/// — against the `CodeSigningConfig` structure that service answers the create with
/// (`smithy_query(query="shape",shape="CodeSigningConfig")`, whose required
/// `CodeSigningConfigId` and `CodeSigningConfigArn` are both members no create accepts).
pub(in crate::state) const CODE_SIGNING_CONFIG_ATTRIBUTES: &[&str] = &[
    CODE_SIGNING_CONFIG_ARN_ATTRIBUTE,
    CODE_SIGNING_CONFIG_ID_ATTRIBUTE,
];

/// The names those two values are published under, which are also the members the answer carries
/// them in, and the member the answer carries the configuration itself under.
const CODE_SIGNING_CONFIG_ARN_ATTRIBUTE: &str = "CodeSigningConfigArn";
const CODE_SIGNING_CONFIG_ID_ATTRIBUTE: &str = "CodeSigningConfigId";
const CODE_SIGNING_CONFIG_MEMBER: &str = "CodeSigningConfig";

/// What AWS Signer models the members of its create as, where that is not text: the numerical
/// value of the validity period.
///
/// Source: `smithy_query(query="shape",shape="SignatureValidityPeriod")` — `value` is an
/// `integer` and `type` an enum. Read through the one walk every arm whose owning model types a
/// member as a number uses ([`modelled_declaration`]), so a template that quoted the value — or
/// fed it through a `Ref` to a `String` parameter — still reaches AWS Signer as the type its
/// model declares.
fn profile_modelled_as(member: &str) -> ModelledScalar {
    match member {
        VALIDITY_PERIOD_VALUE_MEMBER => ModelledScalar::Number,
        _ => ModelledScalar::AsWritten,
    }
}

/// The members `SignatureValidityPeriod` publishes, as the type's property spells them and as
/// AWS Signer's own structure does.
const VALIDITY_PERIOD_PROPERTY_MEMBERS: &[&str] = &["Type", "Value"];
const VALIDITY_PERIOD_VALUE_MEMBER: &str = "value";

/// Create the resource a declaration of either type names, in the service that owns it — so the
/// profile version a configuration trusts is one AWS Signer really minted, and the configuration
/// ARN the stack publishes is one `lambda get-code-signing-config` resolves.
///
/// `Err` is the owning service's own refusal of the create, which is what the resource fails
/// with: a platform AWS Signer publishes no entry for, a profile name that endpoint already
/// holds, a publisher AWS Lambda will not take, a quota the account is already at.
pub(in crate::state) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(kind, &resource.properties, &resource.resource_type)?;
    match kind {
        Kind::SigningProfile => {
            let name = profile_name(resource)?;
            let mut request = profile_members(&resource.properties);
            // The profile carries the tags its declaration asks for plus the ones
            // CloudFormation gives the resource, as `PutSigningProfile`'s own `tags` map — less
            // the keys in AWS's reserved namespace, which that model's `TagKey` admits from no
            // caller (its `@pattern` opens `(?!aws:)`), so sending one would fail a deployment
            // over tags CloudFormation added of its own accord.
            let tags = applicable_tags(&tags_of(&resource.properties, propagated));
            if !tags.is_empty() {
                request.insert("tags".to_string(), tag_map(tags));
            }
            let answered = call_rest_json(
                ctx,
                SIGNER_SIGNING_NAME,
                region,
                "PUT",
                &profile_uri(&name),
                Some(&Value::Object(request)),
            )
            .await?;
            let attributes = profile_attributes(&name, &answered);
            // "Ref returns the Amazon Resource Name (ARN) of the signing profile", and that ARN
            // is the one AWS Signer answered: the account segment inside it is that service's,
            // not a value CloudFormation could have computed.
            let arn = attributes.get(ARN_ATTRIBUTE).cloned().ok_or_else(|| {
                minted_nothing(SIGNER_SIGNING_PROFILE, ARN_MEMBER, &name)
            })?;
            Ok(Created {
                physical_resource_id: Some(arn),
                attributes,
            })
        }
        Kind::CodeSigningConfig => {
            let mut request = code_signing_config_members(&resource.properties);
            // AWS Lambda tells a provisioning call from a client's own and stores the
            // `aws:cloudformation:*` records CloudFormation keeps about the resource, so the
            // whole set it will store travels on the create ([`storable_tags`]).
            let tags = storable_tags(&resource.properties, propagated);
            if !tags.is_empty() {
                request.insert(TAGS_PROPERTY.to_string(), tag_map(tags));
            }
            let answered = call_rest_json(
                ctx,
                LAMBDA_SIGNING_NAME,
                region,
                "POST",
                CODE_SIGNING_CONFIGS_URI,
                Some(&Value::Object(request)),
            )
            .await?;
            let attributes = code_signing_config_attributes(&answered);
            // "Ref returns the code signing configuration ARN", which carries the `csc-` id AWS
            // Lambda minted — no value CloudFormation could have computed either.
            let arn = attributes
                .get(CODE_SIGNING_CONFIG_ARN_ATTRIBUTE)
                .cloned()
                .ok_or_else(|| {
                    minted_nothing(
                        LAMBDA_CODE_SIGNING_CONFIG,
                        CODE_SIGNING_CONFIG_ARN_ATTRIBUTE,
                        &resource.logical_id,
                    )
                })?;
            Ok(Created {
                physical_resource_id: Some(arn),
                attributes,
            })
        }
    }
}

/// Whether the owning service reports the created resource ready.
///
/// Nothing is asked, and nothing waits: `PutSigningProfile` answers a profile AWS Signer reports
/// `Active` — `GetSigningProfile` resolves it and `StartSigningJob` accepts it at once — and
/// `CreateCodeSigningConfig` answers a configuration a function may be bound to immediately, so
/// neither resource has a transient state to settle out of.
pub(in crate::state) fn readiness() -> Readiness {
    Readiness::Ready
}

/// Whether the owning service has finished removing a deleted resource.
///
/// Nothing is asked of either: `CancelSigningProfile` takes the profile out of service as it
/// answers and `DeleteCodeSigningConfig` takes the configuration away, and neither service
/// reports a state a removed one is still being deleted in.
pub(in crate::state) fn removal() -> Removal {
    Removal::Gone
}

/// Apply a CHANGED declaration to the resource the stack already has.
///
/// `UpdateCodeSigningConfig` takes every input member of its type
/// ([`CODE_SIGNING_CONFIG_MEMBERS`]), so a changed declaration of one is applied to the
/// configuration the stack created and nothing is replaced. A signing PROFILE has no such call:
/// AWS Signer publishes none that edits one, so every property of that type but its tags is
/// create-only ([`PROFILE_CREATE_ONLY_PROPERTIES`]) and a changed declaration is reported as not
/// applied rather than as a success that dropped the caller's change.
pub(in crate::state) async fn update(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    match kind {
        Kind::SigningProfile => Ok(None),
        Kind::CodeSigningConfig => {
            // The DECLARED document, not the record's: by the time this is reached the resource
            // carries the properties it was CREATED with, so a property the new declaration
            // introduces is only in `declared`.
            refuse_unapplied_properties(kind, declared, &resource.resource_type)?;
            let answered = call_rest_json(
                ctx,
                LAMBDA_SIGNING_NAME,
                region,
                "PUT",
                &code_signing_config_uri(&resource.physical_resource_id),
                Some(&Value::Object(code_signing_config_members(declared))),
            )
            .await?;
            Ok(Some(Created::attributes(code_signing_config_attributes(
                &answered,
            ))))
        }
    }
}

/// Take the resource a stack created away again, addressed by what its physical id names: the
/// profile name inside the profile ARN, and the configuration ARN itself.
///
/// A resource the owning service no longer holds is already in the state the delete asks for,
/// judged on the CODE and never on a message.
pub(in crate::state) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let (signing_name, uri) = match kind {
        Kind::SigningProfile => {
            // The profile is addressed by its NAME, which the ARN this resource publishes
            // carries as its last segment. An id that is no profile ARN names nothing this
            // delete could remove — a create that never answered.
            let Some(name) = profile_name_of(&resource.physical_resource_id) else {
                return Ok(());
            };
            (SIGNER_SIGNING_NAME, profile_uri(&name))
        }
        Kind::CodeSigningConfig => {
            if resource.physical_resource_id.is_empty() {
                return Ok(());
            }
            (
                LAMBDA_SIGNING_NAME,
                code_signing_config_uri(&resource.physical_resource_id),
            )
        }
    };
    match call_rest_json(ctx, signing_name, region, "DELETE", &uri, None).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as the owning service reports it, for drift detection.
///
/// `GetSigningProfile` and `GetCodeSigningConfig` each answer the resource's own structure, whose
/// members are the ones the type declares its properties with, so each answer maps onto the
/// property vocabulary one for one. A resource the owning service no longer holds was deleted
/// ([`NOT_FOUND`]).
pub(in crate::state) async fn actual_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let (signing_name, uri) = match kind {
        Kind::SigningProfile => {
            let Some(name) = profile_name_of(&resource.physical_resource_id) else {
                return Ok(None);
            };
            (SIGNER_SIGNING_NAME, profile_uri(&name))
        }
        Kind::CodeSigningConfig => (
            LAMBDA_SIGNING_NAME,
            code_signing_config_uri(&resource.physical_resource_id),
        ),
    };
    let described = match call_rest_json(ctx, signing_name, region, "GET", &uri, None).await {
        Ok(described) => described,
        Err(refusal) if refusal.code == NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let mut configuration = Map::new();
    match kind {
        Kind::SigningProfile => {
            if let Some(platform) = described.get("platformId") {
                configuration.insert(PLATFORM_ID_PROPERTY.to_string(), platform.clone());
            }
            if let Some(period) = described.get("signatureValidityPeriod") {
                configuration.insert(
                    VALIDITY_PERIOD_PROPERTY.to_string(),
                    upper_cased_members(period),
                );
            }
        }
        Kind::CodeSigningConfig => {
            let Some(config) = described.get(CODE_SIGNING_CONFIG_MEMBER) else {
                return Ok(None);
            };
            for member in CODE_SIGNING_CONFIG_MEMBERS {
                // AWS Lambda renders `Description` on every READ of a configuration, as the
                // EMPTY string for one nobody described — that is the member of the shape its
                // answer carries rather than a description the resource holds, so an empty one
                // is no value to compare a declaration against.
                let stated = config
                    .get(*member)
                    .filter(|value| value.as_str() != Some(""));
                if let Some(value) = stated {
                    configuration.insert((*member).to_string(), value.clone());
                }
            }
        }
    }
    Ok(Some(Value::Object(configuration)))
}

/// The members of `PutSigningProfile`'s body a declaration states: the platform and the validity
/// period, each read as the type AWS Signer models it
/// ([`profile_modelled_as`]). The property and the member are the same name with the initial
/// character cased differently, which is the whole of the mapping for this call.
fn profile_members(properties: &Value) -> Map<String, Value> {
    let mut request = Map::new();
    if let Some(platform) = declared(properties, PLATFORM_ID_PROPERTY) {
        request.insert("platformId".to_string(), platform.clone());
    }
    if let Some(period) = declared(properties, VALIDITY_PERIOD_PROPERTY) {
        let members = lower_cased_members(period);
        request.insert(
            "signatureValidityPeriod".to_string(),
            modelled_declaration(
                "signatureValidityPeriod",
                &members,
                &profile_modelled_as,
            ),
        );
    }
    request
}

/// The members of `CreateCodeSigningConfig`'s body — and of `UpdateCodeSigningConfig`'s, which
/// takes the same three — as a declaration states them: the property and the member are spelled
/// identically, so each declared value travels as written.
fn code_signing_config_members(properties: &Value) -> Map<String, Value> {
    let mut request = Map::new();
    for member in CODE_SIGNING_CONFIG_MEMBERS {
        if let Some(value) = declared(properties, member) {
            request.insert((*member).to_string(), value.clone());
        }
    }
    request
}

/// The attributes the signing profile publishes, read off what AWS Signer answered: the ARN, the
/// version and the version ARN it minted, beside the name the profile was created under.
fn profile_attributes(name: &str, answered: &Value) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    attributes.insert(PROFILE_NAME_ATTRIBUTE.to_string(), name.to_string());
    for (attribute, member) in [
        (ARN_ATTRIBUTE, ARN_MEMBER),
        (PROFILE_VERSION_ATTRIBUTE, PROFILE_VERSION_MEMBER),
        (PROFILE_VERSION_ARN_ATTRIBUTE, PROFILE_VERSION_ARN_MEMBER),
    ] {
        if let Some(value) = reported_text(answered, member) {
            attributes.insert(attribute.to_string(), value);
        }
    }
    attributes
}

/// The attributes the code signing configuration publishes, read off the `CodeSigningConfig`
/// structure AWS Lambda answered with: the id it minted and the ARN around it.
fn code_signing_config_attributes(answered: &Value) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    let Some(config) = answered.get(CODE_SIGNING_CONFIG_MEMBER) else {
        return attributes;
    };
    for attribute in CODE_SIGNING_CONFIG_ATTRIBUTES {
        if let Some(value) = reported_text(config, attribute) {
            attributes.insert((*attribute).to_string(), value);
        }
    }
    attributes
}

/// One member of an answer as the text it carries, and `None` for a member the answer does not
/// carry or carries empty — an identifier nothing minted is what a stack must never publish.
fn reported_text(answered: &Value, member: &str) -> Option<String> {
    answered
        .get(member)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

/// The refusal for a create whose answer carried no identifier at all: the resource has no
/// handle for a reference to it to resolve to, so it is failed rather than reported created.
fn minted_nothing(resource_type: &str, member: &str, named: &str) -> Refusal {
    Refusal {
        code: "InvalidRequest".to_string(),
        message: format!(
            "the service that owns {resource_type} reported no {member} for the resource it \
             created for {named}, which is what a reference to this resource resolves to"
        ),
    }
}

/// The name the profile is created under: the identifier CloudFormation computed for the
/// resource, which is the name the declaration's own `ProfileName` asked for where it states one
/// and a generated name where it states none
/// ([`crate::state::template::declared_name_property`] reads it).
fn profile_name(resource: &StoredResource) -> Result<String, Refusal> {
    match resource.physical_resource_id.as_str() {
        "" => Err(Refusal {
            code: "InvalidRequest".to_string(),
            message: format!(
                "{SIGNER_SIGNING_PROFILE} is created under the identifier CloudFormation \
                 computed for the resource, and this one has none"
            ),
        }),
        name => Ok(name.to_string()),
    }
}

/// The profile NAME one signing-profile ARN carries, or `None` for a value that is no profile's
/// ARN.
///
/// Read the way AWS Signer itself builds one — `arn:<partition>:signer:<region>:<account>:/\
/// signing-profiles/<name>` — so the two cannot disagree about which profile an ARN names. A
/// VERSION ARN carries the version beneath the name and names a version rather than the profile,
/// so it is not one either.
fn profile_name_of(arn: &str) -> Option<String> {
    let (_, path) = arn.split_once(PROFILE_ARN_PATH)?;
    match path.is_empty() || path.contains('/') {
        true => None,
        false => Some(path.to_string()),
    }
}

/// The resource path every signing-profile ARN carries, which is also the URI the per-profile
/// operations bind ([`profile_uri`]).
const PROFILE_ARN_PATH: &str = ":/signing-profiles/";

/// The URI the per-profile operations are bound to (`/signing-profiles/{profileName}`, those
/// operations' own `http` bindings), with the name written as ONE path segment so a name outside
/// the modelled pattern is refused by that operation's own validation instead of addressing a
/// different one.
fn profile_uri(name: &str) -> String {
    format!("/signing-profiles/{}", percent_encoded(name))
}

/// The URI `CreateCodeSigningConfig` is bound to (`POST /2020-04-22/code-signing-configs`, that
/// model's own `http` binding).
const CODE_SIGNING_CONFIGS_URI: &str = "/2020-04-22/code-signing-configs";

/// The URI the per-configuration operations are bound to
/// (`/2020-04-22/code-signing-configs/{CodeSigningConfigArn}`), the ARN written as one path
/// segment for the reason the profile's name is.
fn code_signing_config_uri(arn: &str) -> String {
    format!("{CODE_SIGNING_CONFIGS_URI}/{}", percent_encoded(arn))
}

/// A CloudFormation tag list as a tag MAP takes it: the key-value pairs as the map's own
/// entries, which is the one form either create accepts a tag set in.
fn tag_map(tags: Vec<(String, String)>) -> Value {
    Value::Object(
        tags.into_iter()
            .map(|(key, value)| (key, Value::String(value)))
            .collect(),
    )
}

/// One structure's members with their initial character LOWER-cased, which is the rule that turns
/// a resource type's property name into the API member it is
/// ([`crate::state::provisioning::lower_camel`]): `SignatureValidityPeriod`'s `Type` and `Value`
/// are AWS Signer's own `type` and `value`.
fn lower_cased_members(value: &Value) -> Value {
    let Value::Object(members) = value else {
        return value.clone();
    };
    Value::Object(
        members
            .iter()
            .map(|(name, held)| (super::lower_camel(name), held.clone()))
            .collect(),
    )
}

/// The inverse, for reading an answer back in the type's own property vocabulary.
fn upper_cased_members(value: &Value) -> Value {
    let Value::Object(members) = value else {
        return value.clone();
    };
    Value::Object(
        members
            .iter()
            .map(|(name, held)| (super::upper_camel(name), held.clone()))
            .collect(),
    )
}

/// One declared property, as the template evaluated it.
fn declared<'a>(properties: &'a Value, name: &str) -> Option<&'a Value> {
    properties.get(name).filter(|value| !value.is_null())
}

/// The declaration's properties held to what these arms apply, inside the validity period as well
/// as at the top level: a resource reported created with less than its declaration asked for is
/// the shallow success refusing avoids.
fn refuse_unapplied_properties(
    kind: Kind,
    properties: &Value,
    resource_type: &str,
) -> Result<(), Refusal> {
    let published = match kind {
        Kind::SigningProfile => PROFILE_PROPERTIES,
        Kind::CodeSigningConfig => CODE_SIGNING_CONFIG_PROPERTIES,
    };
    refuse_unpublished(properties, resource_type, published)?;
    if kind == Kind::SigningProfile {
        if let Some(period) = declared(properties, VALIDITY_PERIOD_PROPERTY) {
            refuse_unpublished(
                period,
                &format!("{resource_type}'s {VALIDITY_PERIOD_PROPERTY}"),
                VALIDITY_PERIOD_PROPERTY_MEMBERS,
            )?;
        }
    }
    Ok(())
}

/// Every member of `properties` held to `published`, refused by name where it is not one of them.
fn refuse_unpublished(
    properties: &Value,
    named: &str,
    published: &[&str],
) -> Result<(), Refusal> {
    let Value::Object(members) = properties else {
        return Ok(());
    };
    for member in members.keys() {
        if published.contains(&member.as_str()) {
            continue;
        }
        return Err(Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!("this emulator does not apply the {member} property of {named}"),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests;
